//! Окно: боковая панель и карточки, цвета темы «Глина».

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Layout, Margin,
    Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, ViewportCommand, pos2, vec2,
};

use crate::app::{App, AppVolume, Audio, AudioCommand, Connection, Endpoint, Volume, anc_name, slot_name};
use crate::headset::{Anc, AncMode, BALANCE_CENTER, Change, SIDETONE_MAX, State};
use crate::i18n::{self, tr};
use crate::protocol::{BANDS, Bands, FREQUENCIES};
use crate::settings::{Rule, Settings};
use crate::{mix, paint};

const fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const BG: Color32 = rgb(paint::BG);
const SIDE: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const CARD: Color32 = rgb(paint::CARD);
const LINE: Color32 = rgb(paint::LINE);
const HOVER: Color32 = Color32::from_rgb(0x3C, 0x3C, 0x3A);
const TEXT: Color32 = rgb(paint::TEXT);
const DIM: Color32 = rgb(paint::DIM);
const ACCENT: Color32 = rgb(paint::ACCENT);
/// Тонкая кромка карточки, чтобы она не сливалась с фоном.
const EDGE: Stroke = Stroke { width: 1.0, color: Color32::from_rgb(0x42, 0x42, 0x40) };
const RED: Color32 = Color32::from_rgb(0xE5, 0x48, 0x4D);
const GREEN: Color32 = Color32::from_rgb(0x5F, 0xB3, 0x6A);

/// Цвета, которые сочетаются с терракотой: у каждого раздела свой, чтобы их было видно сразу.
const HUES: [Color32; 5] = [
    Color32::from_rgb(0xE0, 0x86, 0x68),
    Color32::from_rgb(0xC3, 0xA0, 0xDC),
    Color32::from_rgb(0x9C, 0xC4, 0x8A),
    Color32::from_rgb(0x8A, 0xB4, 0xD8),
    Color32::from_rgb(0xE0, 0xB3, 0x6A),
];

const EQ_LIMIT: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Sound,
    Equalizer,
    Mic,
    Headset,
    Program,
}

const PAGES: [Page; 5] = [Page::Sound, Page::Equalizer, Page::Mic, Page::Headset, Page::Program];

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Sound => tr("Звук", "Sound", "Sunet"),
            Page::Equalizer => tr("Эквалайзер", "Equalizer", "Egalizator"),
            Page::Mic => tr("Микрофон", "Microphone", "Microfon"),
            Page::Headset => tr("Наушники", "Headset", "Căști"),
            Page::Program => tr("Программа", "Program", "Program"),
        }
    }

    pub fn from_index(i: usize) -> Self {
        PAGES[i.min(PAGES.len() - 1)]
    }
}

pub struct Window {
    app: App,
    page: Page,
    /// Значение под пальцем: наушники отвечают с задержкой, ползунок не должен прыгать назад.
    drafts: HashMap<Id, (f32, Instant)>,
    slot: Option<u8>,
    bands: Option<(u8, Bands)>,
    mic_bands: Option<Bands>,
    rule: (String, u8),
    autostart: bool,
    textures: HashMap<String, egui::TextureHandle>,
    /// Закрытие окна прячет его в трей.
    hide_on_close: bool,
}

pub fn style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("onest".into(), std::sync::Arc::new(FontData::from_static(paint::FONT)));
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "onest".into());
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    let v = &mut style.visuals;
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = BG;
    v.override_text_color = Some(TEXT);
    v.window_stroke = Stroke::new(1.0, LINE);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, BG);
    v.hyperlink_color = ACCENT;
    let r = CornerRadius::same(8);
    for (w, fill) in [
        (&mut v.widgets.noninteractive, CARD),
        (&mut v.widgets.inactive, HOVER),
        (&mut v.widgets.hovered, LINE),
        (&mut v.widgets.active, LINE),
        (&mut v.widgets.open, LINE),
    ] {
        w.corner_radius = r;
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0, TEXT);
        w.expansion = 0.0;
    }
    style.spacing.item_spacing = vec2(10.0, 10.0);
    style.spacing.button_padding = vec2(14.0, 7.0);
    style.spacing.interact_size.y = 32.0;
    for (kind, size) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Small, 13.0)]
    {
        style.text_styles.insert(kind, FontId::proportional(size));
    }
    ctx.set_style_of(egui::Theme::Dark, style);
}

fn card<R>(ui: &mut Ui, title: &str, hint: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(EDGE)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(16.0));
            if !hint.is_empty() {
                ui.add_space(-6.0);
                ui.label(RichText::new(hint).size(13.5).color(DIM));
            }
            ui.add_space(2.0);
            body(ui)
        })
        .inner
}

/// Ряд кнопок, выбрана одна.
fn segments<T: Copy + PartialEq>(ui: &mut Ui, current: Option<T>, items: &[(T, String)]) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (value, name) in items {
            let on = current == Some(*value);
            let (fill, ink) = if on { (ACCENT, BG) } else { (HOVER, TEXT) };
            let button = egui::Button::new(RichText::new(name).color(ink)).fill(fill);
            if ui.add_enabled(current.is_some(), button).clicked() && !on {
                picked = Some(*value);
            }
        }
    });
    picked
}

fn toggle(ui: &mut Ui, on: Option<bool>, title: &str, hint: &str) -> Option<bool> {
    let mut picked = None;
    ui.horizontal(|ui| {
        let sense = if on.is_some() { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(40.0, 24.0), sense);
        let value = on.unwrap_or(false);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, on.is_some(), value, title));
        let t = ui.ctx().animate_bool(response.id, value);
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(12), LINE.lerp_to_gamma(ACCENT, t));
        if response.has_focus() {
            p.rect_stroke(rect.expand(2.0), CornerRadius::same(14), Stroke::new(1.5, TEXT), StrokeKind::Outside);
        }
        p.circle_filled(
            pos2(rect.left() + 12.0 + 16.0 * t, rect.center().y),
            9.0,
            if on.is_some() { TEXT } else { DIM },
        );
        if response.clicked() {
            picked = Some(!value);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(title);
            if !hint.is_empty() {
                ui.label(RichText::new(hint).size(13.5).color(DIM));
            }
        });
    });
    picked
}

fn keyboard_step(ui: &Ui, response: &Response) -> f32 {
    if !response.has_focus() {
        return 0.0;
    }
    ui.memory_mut(|m| {
        let filter = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        m.set_focus_lock_filter(response.id, filter);
    });
    ui.input(|i| {
        let n = |k| i.num_presses(k) as f32;
        n(egui::Key::ArrowRight) + n(egui::Key::ArrowUp) - n(egui::Key::ArrowLeft) - n(egui::Key::ArrowDown)
    })
}

fn connection_line(ui: &mut Ui, connection: Connection) {
    let (color, text) = match connection {
        Connection::Radio => (GREEN, tr("2,4 ГГц", "2.4 GHz", "2,4 GHz")),
        Connection::Cable => (GREEN, tr("Кабель", "Cable", "Cablu")),
        Connection::Bluetooth => (GREEN, "Bluetooth"),
        Connection::Off => (DIM, tr("Наушники выключены", "The headset is off", "Căștile sunt oprite")),
        Connection::None => (DIM, tr("Не подключены", "Not connected", "Neconectate")),
    };
    let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(dot.center(), 4.0, color);
    ui.label(RichText::new(text).size(14.0).color(DIM));
}

fn missing(ui: &mut Ui) {
    ui.label(
        RichText::new(tr(
            "Наушники не сообщают это значение",
            "The headset does not report this",
            "Căștile nu raportează această valoare",
        ))
        .color(DIM),
    );
}

impl Window {
    pub fn new(app: App, hide_on_close: bool, page: Page) -> Self {
        Self {
            app,
            page,
            drafts: HashMap::new(),
            slot: None,
            bands: None,
            mic_bands: None,
            rule: (String::new(), 1),
            autostart: crate::sys::autostart(),
            textures: HashMap::new(),
            hide_on_close,
        }
    }

    fn draft(&mut self, id: Id, real: Option<f32>, dragging: bool) -> Option<f32> {
        let real = real?;
        match self.drafts.get(&id) {
            Some((v, at)) if dragging || (at.elapsed() < Duration::from_millis(1200) && *v != real) => Some(*v),
            Some(_) => {
                self.drafts.remove(&id);
                Some(real)
            }
            None => Some(real),
        }
    }

    /// Горизонтальный ползунок. Возвращает новое целое значение.
    fn slider(&mut self, ui: &mut Ui, id: &str, real: Option<f32>, max: f32, unit: &str) -> Option<f32> {
        let id = Id::unique(id);
        let mut result = None;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 60.0).clamp(60.0, 460.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
            let sense = if real.is_some() { Sense::click_and_drag() } else { Sense::hover() };
            let response = ui.interact(rect, id, sense);
            let value = self.draft(id, real, response.dragged());
            let span = (rect.left() + 9.0, rect.right() - 9.0);
            let mut shown = value.unwrap_or(0.0);
            let mut new = shown;
            if let Some(p) = response.interact_pointer_pos() {
                new = ((p.x - span.0) / (span.1 - span.0)).clamp(0.0, 1.0) * max;
            }
            new = (new + keyboard_step(ui, &response)).round().clamp(0.0, max);
            if value.is_some() && new != shown {
                self.drafts.insert(id, (new, Instant::now()));
                result = Some(new);
                shown = new;
            }
            response.widget_info(|| egui::WidgetInfo::slider(real.is_some(), shown as f64, id.short_debug_format()));
            let x = span.0 + (span.1 - span.0) * shown / max;
            let y = rect.center().y;
            let p = ui.painter();
            let bar = |a: f32, b: f32| Rect::from_min_max(pos2(a, y - 3.0), pos2(b, y + 3.0));
            p.rect_filled(bar(rect.left(), rect.right()), CornerRadius::same(3), LINE);
            if value.is_some() {
                p.rect_filled(bar(rect.left(), x), CornerRadius::same(3), ACCENT);
                let r = if response.hovered() || response.has_focus() { 9.0 } else { 8.0 };
                p.circle_filled(pos2(x, y), r, TEXT);
            }
            let text = value.map_or("—".into(), |_| format!("{shown}{unit}"));
            ui.label(RichText::new(text).color(DIM));
        });
        result
    }

    /// Барабан колеса: рифлёная полоса, которую тянут в сторону игры или чата.
    fn wheel(&mut self, ui: &mut Ui, real: Option<u8>) -> Option<u8> {
        let id = Id::unique("wheel");
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
        let sense = if real.is_some() { Sense::click_and_drag() } else { Sense::hover() };
        let response = ui.interact(rect, id, sense);
        let value = self.draft(id, real.map(f32::from), response.dragged());
        let shown = value.unwrap_or(BALANCE_CENTER as f32);
        let span = (rect.left() + 26.0, rect.right() - 26.0);
        let mut new = shown;
        if let Some(p) = response.interact_pointer_pos() {
            new = ((p.x - span.0) / (span.1 - span.0)).clamp(0.0, 1.0) * 20.0;
        }
        new = (new + keyboard_step(ui, &response)).round().clamp(0.0, 20.0);
        if response.double_clicked() {
            new = BALANCE_CENTER as f32;
        }
        let changed = value.is_some() && new != shown;
        if changed {
            self.drafts.insert(id, (new, Instant::now()));
        }
        response.widget_info(|| {
            egui::WidgetInfo::slider(
                real.is_some(),
                new as f64,
                tr("Баланс игры и чата", "Game and chat balance", "Balans joc și chat"),
            )
        });
        let t = ui.ctx().animate_value_with_time(id.with("x"), if changed { new } else { shown }, 0.09);
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, CornerRadius::same(12), SIDE);
        let x = span.0 + (span.1 - span.0) * t / 20.0;
        let mid = rect.center().x;
        if value.is_some() {
            let glow = Rect::from_x_y_ranges(x.min(mid)..=x.max(mid), rect.y_range());
            p.rect_filled(glow, CornerRadius::ZERO, ACCENT.gamma_multiply(0.16));
        }
        // Рёбра стоят плотнее к краям, как у настоящего цилиндра, и едут вместе с балансом.
        let count = 46;
        let turn = (t - 10.0) * 0.055;
        for i in 0..count {
            let a = ((i as f32 / count as f32 + turn).rem_euclid(1.0) - 0.5) * std::f32::consts::PI;
            let rx = mid + a.sin() * (rect.width() / 2.0 - 4.0);
            let light = a.cos();
            let lit = value.is_some() && (rx - mid) * (x - mid) > 0.0 && (rx - mid).abs() <= (x - mid).abs();
            let base = if lit { ACCENT } else { DIM };
            let half = 10.0 + 14.0 * light;
            p.line_segment(
                [pos2(rx, rect.center().y - half), pos2(rx, rect.center().y + half)],
                Stroke::new(1.0 + 1.5 * light, base.gamma_multiply(0.18 + 0.5 * light)),
            );
        }
        if value.is_some() {
            let mark = Rect::from_center_size(pos2(x, rect.center().y), vec2(6.0, 54.0));
            p.rect_filled(mark, CornerRadius::same(3), TEXT);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.5, DIM), StrokeKind::Inside);
        }
        changed.then_some(new as u8)
    }

    fn volume(&mut self, ui: &mut Ui, title: &str, endpoint: Endpoint, volume: Option<Volume>) {
        ui.label(title);
        ui.add_space(-6.0);
        ui.horizontal(|ui| {
            let muted = volume.is_some_and(|v| v.muted);
            let name = if muted {
                tr("Включить", "Unmute", "Pornește")
            } else {
                tr("Заглушить", "Mute", "Oprește")
            };
            let button = egui::Button::new(RichText::new(name).color(if muted { BG } else { TEXT }))
                .fill(if muted { ACCENT } else { HOVER })
                .min_size(vec2(108.0, 0.0));
            if ui.add_enabled(volume.is_some(), button).clicked() {
                self.app.audio(AudioCommand::Mute(endpoint, !muted));
            }
            let id = format!("volume {endpoint:?}");
            if let Some(v) = self.slider(ui, &id, volume.map(|v| v.level as f32), 100.0, "%") {
                self.app.audio(AudioCommand::Level(endpoint, v as u8));
            }
        });
    }

    fn page_sound(&mut self, ui: &mut Ui, s: &Snapshot) {
        self.elsewhere(ui, s);
        let bluetooth = s.connection == Connection::Bluetooth;
        let hint = if bluetooth {
            tr(
                "По Bluetooth баланс делает программа: меняет громкость игр и приложений для общения",
                "Over Bluetooth the program does the balance by changing the volume of games and chat apps",
                "Prin Bluetooth balansul îl face programul: schimbă volumul jocurilor și al aplicațiilor de chat",
            )
        } else {
            tr(
                "То же, что колесо на наушниках. Двойной щелчок ставит середину",
                "Same as the wheel on the headset. Double-click to center",
                "La fel ca rotița de pe căști. Dublu clic pentru mijloc",
            )
        };
        card(ui, tr("Игра и чат", "Game and chat", "Joc și chat"), hint, |ui| {
            let (game, chat) = mix::levels(s.balance.unwrap_or(BALANCE_CENTER));
            ui.horizontal(|ui| {
                let side =
                    |v: f32| if s.balance.is_some() { format!("{}%", (v * 100.0).round()) } else { String::new() };
                ui.label(RichText::new(tr("Игра", "Game", "Joc")).size(20.0));
                ui.label(RichText::new(side(game)).color(DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(tr("Чат", "Chat", "Chat")).size(20.0));
                    ui.label(RichText::new(side(chat)).color(DIM));
                });
            });
            if let Some(v) = self.wheel(ui, s.balance) {
                self.app.set_balance(v);
            }
            if !bluetooth && s.balance.is_some() && !s.audio.defaults_set && !s.audio.elsewhere {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let name = tr("Развести игру и чат", "Split game and chat", "Separă jocul de chat");
                    if ui.button(name).clicked() {
                        self.app.audio(AudioCommand::SetDefaults);
                    }
                    ui.label(
                        RichText::new(tr(
                            "Звук Windows пойдёт в Game, голосовая связь в Chat. Иначе колесу нечего смешивать",
                            "Windows sound goes to Game, voice calls to Chat. Otherwise the wheel has nothing to mix",
                            "Sunetul Windows merge în Game, vocea în Chat. Altfel rotița nu are ce amesteca",
                        ))
                        .size(13.5)
                        .color(DIM),
                    );
                });
            }
        });
        card(ui, tr("Громкость", "Volume", "Volum"), "", |ui| {
            if bluetooth {
                self.volume(ui, "Bluetooth", Endpoint::Bluetooth, s.audio.bluetooth);
            } else {
                self.volume(ui, tr("Игра", "Game", "Joc"), Endpoint::Game, s.audio.game);
                self.volume(ui, tr("Чат", "Chat", "Chat"), Endpoint::Chat, s.audio.chat);
            }
        });
        card(ui, tr("Программы", "Programs", "Programe"), "", |ui| self.apps(ui, &s.apps));
        if !bluetooth {
            card(ui, tr("Шум вокруг", "Surroundings", "Zgomot exterior"), "", |ui| {
                self.anc(ui, s.headset.anc)
            });
        }
    }

    /// Громкость каждой программы. Щелчок по значку глушит.
    fn apps(&mut self, ui: &mut Ui, apps: &[AppVolume]) {
        if apps.is_empty() {
            let text = tr("Сейчас в наушниках тихо", "Nothing is playing in the headset", "Nimic nu se aude în căști");
            ui.label(RichText::new(text).color(DIM));
            return;
        }
        for app in apps {
            let name = if app.exe.is_empty() {
                tr("Системные звуки", "System sounds", "Sunete de sistem")
            } else {
                app.name.as_str()
            };
            let muted = app.volume.muted;
            ui.horizontal(|ui| {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                let hint = if muted {
                    tr("Включить", "Unmute", "Pornește")
                } else {
                    tr("Заглушить", "Mute", "Oprește")
                };
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, true, muted, format!("{hint}: {name}"))
                });
                if response.hovered() || response.has_focus() {
                    ui.painter().rect_filled(rect, CornerRadius::same(8), HOVER);
                }
                let tint = if muted { Color32::from_white_alpha(70) } else { Color32::WHITE };
                match self.texture(ui, &app.exe) {
                    Some(id) => {
                        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        ui.painter().image(id, rect.shrink(4.0), uv, tint);
                    }
                    None => {
                        let ink = if muted { DIM } else { ACCENT };
                        let first = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                        ui.painter().rect_filled(rect.shrink(4.0), CornerRadius::same(7), ink.gamma_multiply(0.18));
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, first, FontId::proportional(14.0), ink);
                    }
                }
                if muted {
                    let r = rect.shrink(6.0);
                    ui.painter().line_segment([r.left_bottom(), r.right_top()], Stroke::new(2.0, RED));
                }
                if response.on_hover_text(hint).clicked() {
                    self.app.audio(AudioCommand::AppMute(app.exe.clone(), !muted));
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.spacing_mut().interact_size.y = 20.0;
                    let text = RichText::new(name).size(14.0).color(if muted { DIM } else { TEXT });
                    ui.add(egui::Label::new(text).truncate());
                    let id = format!("app {}", app.exe);
                    if let Some(v) = self.slider(ui, &id, Some(app.volume.level as f32), 100.0, "%") {
                        self.app.audio(AudioCommand::AppLevel(app.exe.clone(), v as u8));
                    }
                });
            });
        }
    }

    fn texture(&mut self, ui: &Ui, exe: &str) -> Option<egui::TextureId> {
        if let Some(t) = self.textures.get(exe) {
            return Some(t.id());
        }
        let picture = self.app.lock().icons.get(exe).cloned()?;
        let image = egui::ColorImage::from_rgba_unmultiplied([picture.0 as usize, picture.1 as usize], &picture.2);
        let texture = ui.ctx().load_texture(exe, image, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.textures.insert(exe.to_string(), texture);
        Some(id)
    }

    /// Окошко у значка: самое нужное, без боковой панели.
    fn panel(&mut self, ui: &mut Ui, s: &Snapshot) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            crate::sys::hide_window(ui.ctx());
        }
        ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, BG);
        let frame = egui::Frame::new().fill(BG).inner_margin(Margin { left: 18, right: 18, top: 14, bottom: 14 });
        egui::CentralPanel::no_frame().frame(frame).show(ui, |ui| {
            let top = ui.cursor().top();
            let area = egui::ScrollArea::vertical().id_salt("panel").auto_shrink([false, true]);
            let height = area.show(ui, |ui| self.panel_content(ui, s)).content_size.y;
            crate::sys::fit_panel(ui.ctx(), top + height + 14.0);
        });
    }

    fn panel_content(&mut self, ui: &mut Ui, s: &Snapshot) {
        let bluetooth = s.connection == Connection::Bluetooth;
        let there = !matches!(s.connection, Connection::None | Connection::Off);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("BlackShark V3 Pro").size(16.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(b) = s.battery {
                    ui.label(RichText::new(format!("{b}%")).size(14.0).color(if b <= 15 { RED } else { TEXT }));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| connection_line(ui, s.connection));
            });
        });
        if let Some(e) = &s.error {
            Self::notice(ui, e);
        }
        let rule = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, LINE));
        };
        self.elsewhere(ui, s);
        if there {
            ui.horizontal(|ui| {
                ui.label(tr("Игра", "Game", "Joc"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(tr("Чат", "Chat", "Chat")));
            });
            if let Some(v) = self.wheel(ui, s.balance) {
                self.app.set_balance(v);
            }
            if !bluetooth {
                let modes = [
                    (AncMode::Off, tr("Выкл.", "Off", "Oprit")),
                    (AncMode::On, tr("Шумодав", "Noise cancelling", "Anti-zgomot")),
                    (AncMode::Ambient, tr("Прозрачность", "Ambient", "Ambiental")),
                ]
                .map(|(m, n)| (m, n.to_string()));
                if let Some(mode) = segments(ui, s.headset.anc.map(|a| a.mode), &modes) {
                    let level = s.headset.anc.map_or(4, |a| a.level);
                    self.app.change(Change::Anc(Anc { mode, level }));
                }
            }
            rule(ui);
            let outputs = if bluetooth {
                vec![(tr("Наушники", "Headset", "Căști"), Endpoint::Bluetooth, s.audio.bluetooth)]
            } else {
                vec![
                    (tr("Игры и музыка", "Games and music", "Jocuri și muzică"), Endpoint::Game, s.audio.game),
                    (tr("Голосовой чат", "Voice chat", "Chat vocal"), Endpoint::Chat, s.audio.chat),
                ]
            };
            for (name, endpoint, volume) in outputs {
                ui.label(RichText::new(name).size(14.0));
                ui.add_space(-8.0);
                if let Some(v) =
                    self.slider(ui, &format!("volume {endpoint:?}"), volume.map(|v| v.level.into()), 100.0, "%")
                {
                    self.app.audio(AudioCommand::Level(endpoint, v as u8));
                }
            }
            rule(ui);
            self.apps(ui, &s.apps);
            rule(ui);
        }
        if ui.button(tr("Все настройки", "All settings", "Toate setările")).clicked() {
            crate::sys::open_full(&self.app);
        }
    }

    /// Звук идёт не в наушники: их громкость ничего не изменит.
    fn elsewhere(&mut self, ui: &mut Ui, s: &Snapshot) {
        if !s.audio.elsewhere {
            return;
        }
        Self::notice(
            ui,
            tr(
                "Звук Windows сейчас идёт не в эти наушники, поэтому громкость ничего не меняет",
                "Windows sound is not going to this headset, so the volume changes nothing",
                "Sunetul Windows nu merge în aceste căști, așa că volumul nu schimbă nimic",
            ),
        );
        if ui.button(tr("Перевести звук в наушники", "Send sound to the headset", "Trimite sunetul în căști")).clicked()
        {
            self.app.audio(AudioCommand::SetDefaults);
        }
    }

    fn anc(&mut self, ui: &mut Ui, anc: Option<Anc>) {
        let modes = [AncMode::Off, AncMode::On, AncMode::Ambient].map(|m| (m, anc_name(m).to_string()));
        if let Some(mode) = segments(ui, anc.map(|a| a.mode), &modes) {
            let level = anc.map_or(4, |a| a.level);
            self.app.change(Change::Anc(Anc { mode, level }));
        }
        if let Some(a) = anc.filter(|a| a.mode == AncMode::On) {
            ui.label(RichText::new(tr("Сила", "Strength", "Intensitate")).color(DIM));
            let levels = [1u8, 2, 3, 4].map(|l| (l, l.to_string()));
            if let Some(level) = segments(ui, Some(a.level), &levels) {
                self.app.change(Change::Anc(Anc { level, ..a }));
            }
        }
    }

    /// Десять вертикальных ползунков. Возвращает готовую кривую, когда палец отпущен.
    fn bands(ui: &mut Ui, id: &str, bands: &mut Bands) -> bool {
        let mut done = false;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 214.0), Sense::hover());
        let (top, bottom) = (rect.top() + 26.0, rect.bottom() - 28.0);
        let y_of = |v: f32| egui::remap(v.clamp(-EQ_LIMIT, EQ_LIMIT), -EQ_LIMIT..=EQ_LIMIT, bottom..=top);
        let step = rect.width() / BANDS as f32;
        let x_of = |i: usize| rect.left() + step * (i as f32 + 0.5);
        let zero = y_of(0.0);
        let p = ui.painter().clone();
        p.line_segment([pos2(rect.left(), zero), pos2(rect.right(), zero)], Stroke::new(1.0, LINE));
        let mut points: Vec<Pos2> = Vec::new();
        for (i, band) in bands.iter_mut().enumerate() {
            let x = x_of(i);
            let area = Rect::from_center_size(pos2(x, rect.center().y), vec2(step.min(44.0), rect.height()));
            let response = ui.interact(area, Id::unique((id, i)), Sense::click_and_drag());
            if response.double_clicked() {
                *band = 0;
                done = true;
            } else if let Some(pointer) = response.interact_pointer_pos()
                && (response.dragged() || response.clicked())
            {
                *band = egui::remap_clamp(pointer.y, top..=bottom, EQ_LIMIT..=-EQ_LIMIT).round() as i8;
            }
            let key = keyboard_step(ui, &response);
            if key != 0.0 {
                *band = (*band + key as i8).clamp(-6, 6);
                done = true;
            }
            done |= response.drag_stopped() || response.clicked();
            let label = format!("{} Hz", FREQUENCIES[i]);
            response.widget_info(|| egui::WidgetInfo::slider(true, *band as f64, &label));
            let y = y_of(*band as f32);
            points.push(pos2(x, y));
            p.line_segment([pos2(x, top), pos2(x, bottom)], Stroke::new(4.0, LINE));
            p.line_segment([pos2(x, zero), pos2(x, y)], Stroke::new(4.0, ACCENT));
            let hot = response.hovered() || response.has_focus();
            p.circle_filled(pos2(x, y), if hot { 9.0 } else { 7.5 }, TEXT);
            let value = if *band > 0 { format!("+{band}") } else { band.to_string() };
            p.text(
                pos2(x, rect.top() + 6.0),
                Align2::CENTER_CENTER,
                value,
                FontId::proportional(13.5),
                if hot { TEXT } else { DIM },
            );
            p.text(
                pos2(x, rect.bottom() - 6.0),
                Align2::CENTER_CENTER,
                FREQUENCIES[i],
                FontId::proportional(13.5),
                DIM,
            );
        }
        p.add(Shape::line(points, Stroke::new(1.5, ACCENT.gamma_multiply(0.45))));
        done
    }

    fn page_equalizer(&mut self, ui: &mut Ui, s: &Snapshot) {
        if s.headset.slots.is_empty() {
            card(ui, tr("Эквалайзер", "Equalizer", "Egalizator"), "", missing);
            return;
        }
        let active = s.headset.active_slot().map(|x| x.index);
        let hint = tr(
            "Хранится в наушниках и переключается их кнопкой, даже без компьютера",
            "Stored in the headset and switched by its button, even without a computer",
            "Păstrat în căști și schimbat cu butonul lor, chiar fără calculator",
        );
        card(ui, tr("Эквалайзер", "Equalizer", "Egalizator"), hint, |ui| {
            let items: Vec<_> =
                s.headset.slots.iter().filter(|x| x.enabled).map(|x| (x.index, slot_name(x.index))).collect();
            let waiting = self.slot.filter(|w| Some(*w) != active);
            if let Some(i) = segments(ui, waiting.or(active), &items) {
                self.slot = Some(i);
                self.bands = None;
                self.app.change(Change::SelectSlot(i));
            }
            if active == self.slot || s.error.is_some() {
                self.slot = None;
            }
            let Some(slot) = s.headset.active_slot() else { return };
            ui.add_space(8.0);
            let mut bands = match self.bands {
                Some((i, b)) if i == slot.index => b,
                _ => slot.bands,
            };
            let done = Self::bands(ui, "eq", &mut bands);
            if bands != slot.bands {
                self.bands = Some((slot.index, bands));
            } else {
                self.bands = None;
            }
            if done && bands != slot.bands {
                self.app.change(Change::SlotBands(slot.index, bands));
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (name, preset) in presets() {
                    let on = slot.bands == preset;
                    if ui.add(egui::Button::new(RichText::new(name).color(if on { ACCENT } else { TEXT }))).clicked() {
                        self.bands = Some((slot.index, preset));
                        self.app.change(Change::SlotBands(slot.index, preset));
                    }
                }
            });
            ui.label(
                RichText::new(tr(
                    "Кнопки записывают готовую кривую в выбранную ячейку. Двойной щелчок по полосе ставит ноль",
                    "These buttons write a ready curve into the selected slot. Double-click a band to zero it",
                    "Butoanele scriu o curbă gata făcută în locul ales. Dublu clic pe o bandă o pune la zero",
                ))
                .size(13.5)
                .color(DIM),
            );
        });
        self.rules(ui, s);
    }

    fn rules(&mut self, ui: &mut Ui, s: &Snapshot) {
        let hint = tr(
            "Пока окно игры впереди, наушники играют с её эквалайзером. Потом вернётся прежний",
            "While the game window is in front, the headset uses its equalizer. Then the previous one returns",
            "Cât timp fereastra jocului e în față, căștile folosesc egalizatorul ei. Apoi revine cel anterior",
        );
        card(ui, tr("Свой звук для игры", "Sound per game", "Sunet pentru fiecare joc"), hint, |ui| {
            let mut remove = None;
            for (i, rule) in s.settings.rules.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(&rule.exe);
                    ui.label(RichText::new(slot_name(rule.slot)).color(DIM));
                    if ui.small_button(tr("Убрать", "Remove", "Șterge")).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.app.edit_settings(|s| {
                    s.rules.remove(i);
                });
            }
            ui.horizontal(|ui| {
                let shown = if self.rule.0.is_empty() {
                    tr("Выберите программу", "Choose a program", "Alegeți un program").to_string()
                } else {
                    self.rule.0.clone()
                };
                egui::ComboBox::from_id_salt("rule app").width(200.0).selected_text(shown).show_ui(ui, |ui| {
                    if s.recent.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                "Откройте игру, и она появится здесь",
                                "Open a game and it will appear here",
                                "Deschideți un joc și va apărea aici",
                            ))
                            .color(DIM),
                        );
                    }
                    for exe in &s.recent {
                        ui.selectable_value(&mut self.rule.0, exe.clone(), exe);
                    }
                });
                egui::ComboBox::from_id_salt("rule slot").width(130.0).selected_text(slot_name(self.rule.1)).show_ui(
                    ui,
                    |ui| {
                        for x in s.headset.slots.iter().filter(|x| x.enabled) {
                            ui.selectable_value(&mut self.rule.1, x.index, slot_name(x.index));
                        }
                    },
                );
                let add = egui::Button::new(tr("Добавить", "Add", "Adaugă"));
                if ui.add_enabled(!self.rule.0.is_empty(), add).clicked() {
                    let rule = Rule { exe: std::mem::take(&mut self.rule.0), slot: self.rule.1 };
                    self.app.edit_settings(|s| {
                        s.rules.retain(|r| r.exe != rule.exe);
                        s.rules.push(rule);
                    });
                }
            });
        });
    }

    fn page_mic(&mut self, ui: &mut Ui, s: &Snapshot) {
        card(ui, tr("Микрофон", "Microphone", "Microfon"), "", |ui| {
            if s.headset.mic_muted == Some(true) {
                ui.label(
                    RichText::new(tr(
                        "Выключен кнопкой на наушниках. Включить можно только ею",
                        "Muted by the button on the headset. Only that button can unmute it",
                        "Oprit de la butonul căștilor. Se poate porni doar de acolo",
                    ))
                    .color(RED),
                );
            }
            self.volume(
                ui,
                tr("Громкость в Windows", "Windows volume", "Volum în Windows"),
                Endpoint::Mic,
                s.audio.mic,
            );
        });
        if s.connection == Connection::Bluetooth {
            return;
        }
        let hint = tr(
            "Слышать себя в наушниках, чтобы не говорить громче, чем нужно",
            "Hear yourself so you do not speak louder than needed",
            "Vă auziți în căști, ca să nu vorbiți prea tare",
        );
        card(ui, tr("Свой голос", "Sidetone", "Vocea proprie"), hint, |ui| {
            let real = s.headset.sidetone.map(f32::from);
            if let Some(v) = self.slider(ui, "sidetone", real, SIDETONE_MAX as f32, "") {
                self.app.change(Change::Sidetone(v as u8));
            }
        });
        card(ui, tr("Тембр микрофона", "Microphone tone", "Timbrul microfonului"), "", |ui| {
            let names = [
                (32, tr("Обычный", "Default", "Implicit")),
                (33, tr("Ровный", "Flat", "Plat")),
                (34, tr("Эфир", "Broadcast", "Radio")),
                (35, tr("Киберспорт", "Esports", "Esports")),
            ]
            .map(|(v, n)| (v, n.to_string()));
            if let Some(v) = segments(ui, s.headset.mic_preset, &names) {
                self.mic_bands = None;
                self.app.change(Change::MicPreset(v));
            }
            let Some(real) = s.headset.mic_bands else { return };
            ui.add_space(8.0);
            let mut bands = self.mic_bands.unwrap_or(real);
            let done = Self::bands(ui, "mic eq", &mut bands);
            self.mic_bands = (bands != real).then_some(bands);
            if done && bands != real {
                self.app.change(Change::MicBands(bands));
            }
        });
    }

    fn page_headset(&mut self, ui: &mut Ui, s: &Snapshot) {
        let h = &s.headset;
        let hint = tr(
            "Колесо на чашке, работает и без этой программы",
            "The wheel on the ear cup, works without this program too",
            "Rotița de pe cupă, merge și fără acest program",
        );
        card(
            ui,
            tr("Что крутит колесо", "What the wheel controls", "Ce reglează rotița"),
            hint,
            |ui| {
                let items = [
                    (0, tr("Игра и чат", "Game and chat", "Joc și chat")),
                    (1, tr("Свой голос", "Sidetone", "Vocea proprie")),
                    (2, tr("Шаги врагов", "Footsteps", "Pașii inamicilor")),
                    (3, tr("Громкость Bluetooth", "Bluetooth volume", "Volum Bluetooth")),
                ]
                .map(|(v, n)| (v, n.to_string()));
                if let Some(v) = segments(ui, h.wheel, &items) {
                    self.app.change(Change::Wheel(v));
                }
            },
        );
        let hint = tr(
            "Когда наушники подключены к донглу и телефону сразу",
            "When the headset is on the dongle and a phone at once",
            "Când căștile sunt conectate la dongle și la telefon simultan",
        );
        card(
            ui,
            tr("Звонок во время игры", "A call during a game", "Apel în timpul jocului"),
            hint,
            |ui| {
                let items = [
                    (0, tr("Смешать", "Mix", "Amestecă")),
                    (1, tr("Приглушить игру", "Lower the game", "Redu jocul")),
                    (2, tr("Заглушить игру", "Mute the game", "Oprește jocul")),
                ]
                .map(|(v, n)| (v, n.to_string()));
                if let Some(v) = segments(ui, h.call_mix, &items) {
                    self.app.change(Change::CallMix(v));
                }
            },
        );
        card(ui, tr("Связь и питание", "Link and power", "Conexiune și alimentare"), "", |ui| {
            let hint = tr(
                "Быстрее звук, меньше дальность и время работы",
                "Faster sound, shorter range and battery life",
                "Sunet mai rapid, rază și autonomie mai mici",
            );
            if let Some(v) =
                toggle(ui, h.low_latency, tr("Самая низкая задержка", "Ultra-low latency", "Latență minimă"), hint)
            {
                self.app.change(Change::LowLatency(v));
            }
            let name = tr("Голосовые подсказки", "Voice prompts", "Mesaje vocale");
            if let Some(v) = toggle(
                ui,
                h.prompts,
                name,
                tr(
                    "Наушники говорят, что включилось",
                    "The headset says what turned on",
                    "Căștile anunță ce s-a pornit",
                ),
            ) {
                self.app.change(Change::Prompts(v));
            }
            ui.add_space(4.0);
            ui.label(tr("Выключаться без звука", "Turn off when idle", "Oprire când nu se aude nimic"));
            let minutes = |v: u8| {
                if v == 0 {
                    tr("Никогда", "Never", "Niciodată").into()
                } else {
                    format!("{v} {}", tr("мин", "min", "min"))
                }
            };
            let mut items: Vec<(u8, String)> = [0, 15, 30, 45, 60].map(|v| (v, minutes(v))).to_vec();
            if let Some(v) = h.auto_off.filter(|v| !items.iter().any(|i| i.0 == *v)) {
                items.push((v, minutes(v)));
            }
            if let Some(v) = segments(ui, h.auto_off, &items) {
                self.app.change(Change::AutoOff(v));
            }
            ui.add_space(4.0);
            ui.label(tr("Огонёк на донгле показывает", "The dongle light shows", "Ledul de pe dongle arată"));
            let items = [
                (0, tr("Связь", "Connection", "Conexiunea")),
                (1, tr("Заряд", "Battery", "Bateria")),
                (2, tr("Только низкий заряд", "Low battery only", "Doar bateria slabă")),
            ]
            .map(|(v, n)| (v, n.to_string()));
            if let Some(v) = segments(ui, h.dongle_led, &items) {
                self.app.change(Change::DongleLed(v));
            }
        });
        if let Some(f) = &h.firmware {
            ui.label(RichText::new(format!("{} {f}", tr("Прошивка", "Firmware", "Firmware"))).size(13.5).color(DIM));
        }
    }

    fn page_program(&mut self, ui: &mut Ui, s: &Snapshot) {
        card(ui, tr("Программа", "Program", "Program"), "", |ui| {
            if let Some(v) = toggle(
                ui,
                Some(self.autostart),
                tr("Запускать вместе с Windows", "Start with Windows", "Pornește odată cu Windows"),
                "",
            ) {
                match crate::sys::set_autostart(v) {
                    Ok(()) => self.autostart = v,
                    Err(e) => self.app.fail(e),
                }
            }
            let hint = tr(
                "Когда крутите колесо или нажимаете кнопки на наушниках",
                "When you turn the wheel or press headset buttons",
                "Când rotiți rotița sau apăsați butoanele căștilor",
            );
            if let Some(v) =
                toggle(ui, Some(s.settings.osd), tr("Плашка на экране", "On-screen panel", "Panou pe ecran"), hint)
            {
                self.app.edit_settings(|s| s.osd = v);
            }
            let hint = tr(
                "Наушники перешли с донгла на Bluetooth или обратно, и звук Windows идёт туда же",
                "When the headset moves between the dongle and Bluetooth, Windows sound moves too",
                "Când căștile trec de la dongle la Bluetooth sau invers, sunetul Windows le urmează",
            );
            let title = tr("Звук вслед за наушниками", "Sound follows the headset", "Sunetul urmează căștile");
            if let Some(v) = toggle(ui, Some(s.settings.follow), title, hint) {
                self.app.edit_settings(|s| s.follow = v);
            }
            let hint = tr(
                "Без значка окошко открывается с панели WinRust или повторным запуском программы",
                "Without it, open the panel from the WinRust bar or by starting the program again",
                "Fără ea, panoul se deschide din bara WinRust sau pornind din nou programul",
            );
            if let Some(v) =
                toggle(ui, Some(s.settings.tray), tr("Значок в трее", "Tray icon", "Pictogramă în bară"), hint)
            {
                self.app.edit_settings(|s| s.tray = v);
            }
            ui.add_space(4.0);
            ui.label(tr("Язык", "Language", "Limbă"));
            use i18n::Setting::*;
            let items = [
                (Auto, tr("Как в Windows", "As in Windows", "Ca în Windows")),
                (Ru, "Русский"),
                (En, "English"),
                (Ro, "Română"),
            ]
            .map(|(v, n)| (v, n.to_string()));
            if let Some(v) = segments(ui, Some(s.settings.language), &items) {
                i18n::set(v);
                self.app.edit_settings(|s| s.language = v);
            }
        });
        card(ui, tr("Клавиши", "Hotkeys", "Taste"), "", |ui| {
            let hint = tr("Работают в любой программе", "Work in any program", "Funcționează în orice program");
            if let Some(v) = toggle(ui, Some(s.settings.hotkeys), tr("Включены", "Enabled", "Active"), hint) {
                self.app.edit_settings(|s| s.hotkeys = v);
            }
            egui::Grid::new("keys").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
                for (key, action) in [
                    ("Ctrl + Alt + PageUp", tr("громче игра", "more game", "mai mult joc")),
                    ("Ctrl + Alt + PageDown", tr("громче чат", "more chat", "mai mult chat")),
                    ("Ctrl + Alt + Home", tr("поровну", "even", "egal")),
                    ("Ctrl + Alt + N", tr("шумоподавление", "noise cancelling", "anularea zgomotului")),
                    ("Ctrl + Alt + M", tr("микрофон", "microphone", "microfon")),
                ] {
                    ui.label(key);
                    ui.label(RichText::new(action).color(DIM));
                    ui.end_row();
                }
            });
        });
        let hint = tr(
            "Для баланса по Bluetooth: эти программы считаются чатом, остальные игрой",
            "For the Bluetooth balance: these programs count as chat, the rest as game",
            "Pentru balansul prin Bluetooth: aceste programe sunt chat, restul sunt joc",
        );
        card(ui, tr("Программы для общения", "Chat programs", "Programe de chat"), hint, |ui| {
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                for (i, exe) in s.settings.chat_apps.iter().enumerate() {
                    if ui.button(format!("{exe}  ×")).on_hover_text(tr("Убрать", "Remove", "Șterge")).clicked()
                    {
                        remove = Some(i);
                    }
                }
            });
            if let Some(i) = remove {
                self.app.edit_settings(|s| {
                    s.chat_apps.remove(i);
                });
            }
            let title = tr("Добавить программу", "Add a program", "Adaugă un program");
            egui::ComboBox::from_id_salt("chat app").width(220.0).selected_text(title).show_ui(ui, |ui| {
                for exe in s.recent.iter().filter(|e| !s.settings.chat_apps.contains(e)) {
                    if ui.selectable_label(false, exe).clicked() {
                        self.app.edit_settings(|s| s.chat_apps.push(exe.clone()));
                    }
                }
            });
        });
        if ui.button(tr("Выйти из программы", "Quit the program", "Închide programul")).clicked() {
            crate::sys::quit();
        }
        ui.label(
            RichText::new(format!(
                "SharkPult {} · {}",
                env!("CARGO_PKG_VERSION"),
                tr("не связана с Razer Inc.", "not affiliated with Razer Inc.", "fără legătură cu Razer Inc.")
            ))
            .size(13.5)
            .color(DIM),
        );
    }

    fn sidebar(&mut self, ui: &mut Ui, s: &Snapshot) {
        ui.add_space(6.0);
        ui.label(RichText::new("BlackShark V3 Pro").size(17.0));
        ui.add_space(-6.0);
        ui.horizontal(|ui| connection_line(ui, s.connection));
        if let Some(b) = s.battery {
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(3), LINE);
            let mut fill = rect;
            fill.set_width(rect.width() * b as f32 / 100.0);
            ui.painter().rect_filled(fill, CornerRadius::same(3), if b <= 15 { RED } else { ACCENT });
            let charging = s.headset.charging == Some(true) && s.connection != Connection::Bluetooth;
            let tail = if charging { tr(", заряжаются", ", charging", ", se încarcă") } else { "" };
            ui.label(RichText::new(format!("{} {b}%{tail}", tr("Заряд", "Battery", "Baterie"))).size(14.0).color(DIM));
        }
        ui.add_space(14.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        for (page, hue) in PAGES.into_iter().zip(HUES) {
            let on = self.page == page;
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, page.name()));
            if on || response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, CornerRadius::same(10), if on { HOVER } else { CARD });
            }
            let ink = if on { TEXT } else { DIM };
            let mark =
                Rect::from_center_size(rect.left_center() + vec2(15.0, 0.0), vec2(4.0, if on { 18.0 } else { 10.0 }));
            ui.painter().rect_filled(mark, CornerRadius::same(2), hue);
            ui.painter().text(
                rect.left_center() + vec2(27.0, 0.0),
                Align2::LEFT_CENTER,
                page.name(),
                FontId::proportional(14.5),
                ink,
            );
            if response.clicked() {
                self.page = page;
            }
        }
    }

    fn notice(ui: &mut Ui, text: &str) {
        egui::Frame::new()
            .fill(ACCENT.gamma_multiply(0.14))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(text).size(14.0));
            });
    }

    fn content(&mut self, ui: &mut Ui, s: &Snapshot) {
        if let Some(e) = &s.error {
            Self::notice(ui, e);
        }
        if s.synapse && matches!(s.connection, Connection::Radio | Connection::Cable) {
            Self::notice(
                ui,
                tr(
                    "Работает Razer Synapse. Он может возвращать свои настройки поверх ваших, закройте его",
                    "Razer Synapse is running. It may put its own settings back over yours, so close it",
                    "Razer Synapse rulează. Poate readuce setările lui peste ale dvs., închideți-l",
                ),
            );
        }
        let headset_page = matches!(self.page, Page::Equalizer | Page::Headset);
        if self.page != Page::Program {
            let text = match s.connection {
                Connection::None => Some(tr(
                    "Вставьте донгл в компьютер или подключите наушники по Bluetooth",
                    "Plug in the dongle or connect the headset over Bluetooth",
                    "Conectați dongle-ul sau căștile prin Bluetooth",
                )),
                Connection::Off => Some(tr(
                    "Включите наушники: держите кнопку питания",
                    "Turn the headset on: hold the power button",
                    "Porniți căștile: țineți apăsat butonul de pornire",
                )),
                Connection::Bluetooth if headset_page => Some(tr(
                    "По Bluetooth наушники не принимают эти настройки. Выставьте их через донгл: они хранятся в самих наушниках",
                    "The headset does not accept these settings over Bluetooth. Set them through the dongle: they stay in the headset",
                    "Căștile nu acceptă aceste setări prin Bluetooth. Reglați-le prin dongle: rămân în căști",
                )),
                _ => None,
            };
            if let Some(t) = text {
                card(ui, self.page.name(), t, |_| ());
                return;
            }
        }
        match self.page {
            Page::Sound => self.page_sound(ui, s),
            Page::Equalizer => self.page_equalizer(ui, s),
            Page::Mic => self.page_mic(ui, s),
            Page::Headset => self.page_headset(ui, s),
            Page::Program => self.page_program(ui, s),
        }
    }
}

fn presets() -> [(&'static str, Bands); 5] {
    [
        (tr("Ровно", "Flat", "Plat"), [0; 10]),
        (tr("Шаги", "Footsteps", "Pași"), [-4, -3, -2, 0, 1, 3, 5, 4, 1, 0]),
        (tr("Бас", "Bass", "Bas"), [6, 5, 3, 1, 0, 0, 0, 1, 1, 1]),
        (tr("Голос", "Voice", "Voce"), [-3, -2, 0, 1, 3, 4, 3, 1, 0, -1]),
        (tr("Музыка", "Music", "Muzică"), [3, 2, 1, 0, -1, 0, 1, 2, 3, 3]),
    ]
}

struct Snapshot {
    connection: Connection,
    battery: Option<u8>,
    balance: Option<u8>,
    headset: State,
    audio: Audio,
    settings: Settings,
    synapse: bool,
    error: Option<String>,
    recent: Vec<String>,
    apps: Vec<AppVolume>,
    panel: bool,
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.hide_on_close && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            crate::sys::hide_window(ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let s = {
            let g = self.app.lock();
            Snapshot {
                connection: g.connection(),
                battery: g.battery(),
                balance: g.balance(),
                headset: g.headset.clone(),
                audio: g.audio.clone(),
                settings: g.settings.clone(),
                synapse: g.synapse,
                error: g.error.as_ref().filter(|e| e.1.elapsed() < Duration::from_secs(8)).map(|e| e.0.clone()),
                recent: g.recent_apps.clone(),
                apps: g.apps.clone(),
                panel: g.panel,
            }
        };
        if s.error.is_some() || !self.drafts.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if s.panel {
            self.panel(ui, &s);
            return;
        }
        let side = egui::Frame::new().fill(SIDE).inner_margin(Margin::symmetric(16, 14));
        egui::Panel::left("side")
            .exact_size(218.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(side)
            .show(ui, |ui| self.sidebar(ui, &s));
        let main = egui::Frame::new().fill(BG).inner_margin(Margin { left: 20, right: 6, top: 16, bottom: 0 });
        egui::CentralPanel::no_frame().frame(main).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(self.page.name()).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 16.0).min(820.0));
                self.content(ui, &s);
                ui.add_space(16.0);
            });
        });
    }
}
