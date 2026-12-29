//! Наушники: что они умеют, чтение и запись с проверкой.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::protocol::{self, Bands, Frame, Kind, Report, cmd, set};

pub const SLOTS: u8 = 9;
pub const BALANCE_MAX: u8 = 20;
pub const BALANCE_CENTER: u8 = 10;
pub const SIDETONE_MAX: u8 = 15;

/// Канал до наушников. `recv` возвращает `None`, если за отведённое время ничего не пришло.
pub trait Link {
    fn send(&mut self, report: &Report) -> Result<(), String>;
    fn recv(&mut self, wait: Duration) -> Result<Option<Report>, String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Устройство пропало, надо открывать заново.
    Link(String),
    NoReply(u8),
    Rejected(u8, u8),
    /// Наушники подтвердили запись, но прочиталось другое.
    Mismatch(u8),
    /// Настройка недоступна или значение вне допустимого.
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AncMode {
    Off,
    On,
    Ambient,
}

impl AncMode {
    fn wire(self) -> u8 {
        match self {
            AncMode::Off => 0,
            AncMode::On => 1,
            AncMode::Ambient => 0x50,
        }
    }

    pub fn next(self) -> Self {
        match self {
            AncMode::Off => AncMode::On,
            AncMode::On => AncMode::Ambient,
            AncMode::Ambient => AncMode::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Anc {
    pub mode: AncMode,
    /// 1..=4, действует только в режиме On.
    pub level: u8,
}

/// Ячейка эквалайзера в памяти наушников.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Slot {
    pub index: u8,
    /// Доступна ли ячейка кнопке на наушниках.
    pub enabled: bool,
    pub active: bool,
    pub bands: Bands,
    order: [u8; 6],
}

/// `None` — наушники не ответили или этой функции нет.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct State {
    pub linked: Option<bool>,
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    pub firmware: Option<String>,
    pub balance: Option<u8>,
    pub anc: Option<Anc>,
    pub slots: Vec<Slot>,
    pub mic_preset: Option<u8>,
    pub mic_bands: Option<Bands>,
    /// Микрофон выключен кнопкой на наушниках.
    pub mic_muted: Option<bool>,
    pub sidetone: Option<u8>,
    pub auto_off: Option<u8>,
    pub low_latency: Option<bool>,
    pub prompts: Option<bool>,
    pub dongle_led: Option<u8>,
    pub call_mix: Option<u8>,
    pub wheel: Option<u8>,
}

fn upto(data: &[u8], max: u8) -> Option<u8> {
    match data {
        [v] if *v <= max => Some(*v),
        _ => None,
    }
}

fn flag(data: &[u8]) -> Option<bool> {
    upto(data, 1).map(|v| v == 1)
}

impl State {
    pub fn active_slot(&self) -> Option<&Slot> {
        self.slots.iter().find(|s| s.active)
    }

    /// Разбирает значение настройки. Плохое значение стирает прежнее: 0xFF значит «наушники не готовы».
    fn apply(&mut self, command: u8, data: &[u8]) {
        match command {
            cmd::LINK => self.linked = data.first().filter(|v| **v <= 1).map(|v| *v == 1),
            cmd::BATTERY => self.battery = upto(data, 100),
            cmd::CHARGING => self.charging = flag(data),
            cmd::BALANCE => self.balance = upto(data, BALANCE_MAX),
            cmd::ANC => {
                self.anc = match data {
                    [m, l] => {
                        let mode = match m {
                            0 => Some(AncMode::Off),
                            1 => Some(AncMode::On),
                            0x50 => Some(AncMode::Ambient),
                            _ => None,
                        };
                        mode.map(|mode| Anc { mode, level: (*l).clamp(1, 4) })
                    }
                    _ => None,
                }
            }
            cmd::MIC_PRESET => self.mic_preset = data.first().copied().filter(|v| data.len() == 1 && valid_preset(*v)),
            cmd::MIC_BANDS => self.mic_bands = protocol::decode_bands(data),
            cmd::MIC_MUTE => self.mic_muted = flag(data),
            cmd::SIDETONE => self.sidetone = upto(data, SIDETONE_MAX),
            cmd::AUTO_OFF => self.auto_off = upto(data, 254),
            cmd::LOW_LATENCY => self.low_latency = flag(data),
            cmd::PROMPTS => {
                self.prompts = match data {
                    [0, v] if *v <= 1 => Some(*v == 1),
                    _ => None,
                }
            }
            cmd::DONGLE_LED => self.dongle_led = upto(data, 2),
            cmd::CALL_MIX => self.call_mix = upto(data, 2),
            cmd::WHEEL => self.wheel = upto(data, 3),
            cmd::FIRMWARE => {
                let known = data.len() >= 4 && data.iter().any(|b| *b != 0xFF);
                self.firmware = known.then(|| data[..4].iter().map(|b| b.to_string()).collect::<Vec<_>>().join("."));
            }
            _ => {}
        }
    }
}

fn valid_preset(v: u8) -> bool {
    (32..=35).contains(&v) || v == 255
}

/// Что поменялось само: крутили колесо, нажали кнопку, сел заряд.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Link(bool),
    Balance(u8),
    MicMuted(bool),
    Anc,
    Battery,
    Equalizer,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Balance(u8),
    Anc(Anc),
    SelectSlot(u8),
    SlotBands(u8, Bands),
    MicPreset(u8),
    MicBands(Bands),
    Sidetone(u8),
    AutoOff(u8),
    LowLatency(bool),
    Prompts(bool),
    DongleLed(u8),
    CallMix(u8),
    Wheel(u8),
}

pub struct Headset<L> {
    link: L,
    route: u8,
    pub state: State,
    frames: Vec<Frame>,
    reply_wait: Duration,
}

impl<L: Link> Headset<L> {
    pub fn new(link: L, wireless: bool) -> Self {
        let route = if wireless { 0x80 } else { 0 };
        let state = State::default();
        Self { link, route, state, frames: Vec::new(), reply_wait: Duration::from_millis(700) }
    }

    fn exchange(&mut self, command: u8, route: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        if !protocol::allowed(command, data.len()) {
            return Err(Error::Invalid);
        }
        self.link.send(&protocol::request(command, route, data)).map_err(Error::Link)?;
        let deadline = Instant::now() + self.reply_wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::NoReply(command));
            }
            let Some(report) = self.link.recv(left).map_err(Error::Link)? else { continue };
            let Some(frame) = protocol::parse(&report) else { continue };
            match frame.kind {
                Kind::Event => self.frames.push(frame),
                Kind::Reply if frame.command == command && frame.route == route => match frame.status {
                    2 => return Ok(frame.data),
                    0 | 1 => {}
                    status => return Err(Error::Rejected(command, status)),
                },
                _ => {}
            }
        }
    }

    fn read(&mut self, command: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        match self.exchange(command, self.route, data) {
            Err(Error::NoReply(_)) => self.exchange(command, self.route, data),
            other => other,
        }
    }

    fn write(&mut self, read: u8, data: &[u8]) -> Result<(), Error> {
        match self.exchange(set(read), self.route, data)?.as_slice() {
            [0] => Ok(()),
            other => Err(Error::Rejected(set(read), other.first().copied().unwrap_or(0xFF))),
        }
    }

    /// Записывает и перечитывает.
    fn write_checked(&mut self, command: u8, data: &[u8]) -> Result<(), Error> {
        self.write(command, data)?;
        let args: &[u8] = if command == cmd::PROMPTS { &data[..1] } else { &[] };
        let back = self.read(command, args)?;
        self.state.apply(command, &back);
        if back == data { Ok(()) } else { Err(Error::Mismatch(command)) }
    }

    fn load(&mut self, command: u8, data: &[u8]) -> Result<(), Error> {
        let value = match self.read(command, data) {
            Ok(v) => v,
            Err(Error::Link(e)) => return Err(Error::Link(e)),
            Err(_) => Vec::new(),
        };
        self.state.apply(command, &value);
        Ok(())
    }

    /// Включены ли наушники. Без радиоканала спрашивать остальное незачем.
    /// Сырые ответы для разбора: донгл говорит, что наушников нет, но так ли это.
    pub fn probe(&mut self) -> Vec<(&'static str, String)> {
        [("link", 0, cmd::LINK), ("battery", self.route, cmd::BATTERY), ("balance", self.route, cmd::BALANCE)]
            .map(|(name, route, command)| (name, format!("{:?}", self.exchange(command, route, &[]))))
            .to_vec()
    }

    pub fn check_link(&mut self) -> Result<bool, Error> {
        if self.route == 0 {
            self.state.linked = Some(true);
            return Ok(true);
        }
        match self.exchange(cmd::LINK, 0, &[]) {
            Ok(v) => self.state.apply(cmd::LINK, &v),
            Err(Error::Link(e)) => return Err(Error::Link(e)),
            Err(_) => self.state.linked = None,
        }
        // Бывает, что донгл про связь молчит, а наушники отвечают.
        if self.state.linked.is_none() {
            self.load(cmd::BATTERY, &[])?;
            self.state.linked = self.state.battery.map(|_| true);
        }
        if self.state.linked != Some(true) {
            self.state = State { linked: Some(false), ..State::default() };
        }
        Ok(self.state.linked == Some(true))
    }

    pub fn refresh_power(&mut self) -> Result<(), Error> {
        self.load(cmd::BATTERY, &[])?;
        self.load(cmd::CHARGING, &[])
    }

    pub fn refresh(&mut self) -> Result<(), Error> {
        if !self.check_link()? {
            return Ok(());
        }
        self.refresh_power()?;
        use cmd::*;
        for command in [
            FIRMWARE,
            BALANCE,
            ANC,
            MIC_PRESET,
            MIC_BANDS,
            MIC_MUTE,
            SIDETONE,
            AUTO_OFF,
            LOW_LATENCY,
            DONGLE_LED,
            CALL_MIX,
            WHEEL,
        ] {
            self.load(command, &[])?;
        }
        self.load(PROMPTS, &[0])?;
        self.refresh_slots()
    }

    pub fn refresh_slots(&mut self) -> Result<(), Error> {
        match self.read_slots() {
            Ok(slots) => self.state.slots = slots,
            Err(Error::Link(e)) => return Err(Error::Link(e)),
            Err(_) => self.state.slots.clear(),
        }
        Ok(())
    }

    fn read_slots(&mut self) -> Result<Vec<Slot>, Error> {
        let mut slots = Vec::new();
        for index in 0..SLOTS {
            let order = self.read(cmd::EQ_ORDER, &[index])?;
            let Ok(order) = <[u8; 6]>::try_from(order.as_slice()) else { continue };
            // Пустые ячейки прошивка помечает 0xFF.
            if order[0] != index || order[2] > 1 || order[3] > 1 {
                continue;
            }
            let bands = self.read_bands(index)?;
            slots.push(Slot { index, enabled: order[2] == 1, active: order[3] == 1, bands, order });
        }
        Ok(slots)
    }

    fn read_bands(&mut self, index: u8) -> Result<Bands, Error> {
        let data = self.read(cmd::EQ_BANDS, &[index])?;
        match data.split_first() {
            Some((i, bands)) if *i == index => protocol::decode_bands(bands).ok_or(Error::Invalid),
            _ => Err(Error::Invalid),
        }
    }

    pub fn change(&mut self, change: Change) -> Result<(), Error> {
        use Change::*;
        match change {
            Balance(v) if v <= BALANCE_MAX => self.write_checked(cmd::BALANCE, &[v]),
            Anc(a) if (1..=4).contains(&a.level) => self.write_checked(cmd::ANC, &[a.mode.wire(), a.level]),
            SelectSlot(i) => self.select_slot(i),
            SlotBands(i, bands) => self.write_slot(i, bands),
            MicPreset(v) if (32..=35).contains(&v) => {
                self.write_checked(cmd::MIC_PRESET, &[v])?;
                self.load(cmd::MIC_BANDS, &[])
            }
            MicBands(bands) => {
                let data = protocol::encode_bands(&bands);
                self.write(cmd::MIC_BANDS, &data)?;
                self.load(cmd::MIC_BANDS, &[])?;
                self.load(cmd::MIC_PRESET, &[])?;
                if self.state.mic_bands == Some(bands) { Ok(()) } else { Err(Error::Mismatch(cmd::MIC_BANDS)) }
            }
            Sidetone(v) if v <= SIDETONE_MAX => {
                self.write(cmd::SIDETONE_ON, &[u8::from(v > 0)])?;
                self.write_checked(cmd::SIDETONE, &[v])
            }
            AutoOff(v) if v < 255 => self.write_checked(cmd::AUTO_OFF, &[v]),
            LowLatency(v) => {
                self.write(cmd::LOW_LATENCY, &[u8::from(v)])?;
                self.state.low_latency = Some(v);
                Ok(())
            }
            Prompts(v) => self.write_checked(cmd::PROMPTS, &[0, u8::from(v)]),
            DongleLed(v) if v <= 2 => self.write_checked(cmd::DONGLE_LED, &[v]),
            CallMix(v) if v <= 2 => self.write_checked(cmd::CALL_MIX, &[v]),
            Wheel(v) if v <= 3 => self.write_checked(cmd::WHEEL, &[v]),
            _ => Err(Error::Invalid),
        }
    }

    /// Запись эквалайзера идёт между «начало» и «конец»: «конец» нужен и после ошибки.
    fn batch(&mut self, body: impl FnOnce(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        self.write(cmd::EQ_BATCH, &[1])?;
        let result = body(self);
        let stop = self.write(cmd::EQ_BATCH, &[2]);
        result.and(stop)
    }

    fn select_slot(&mut self, index: u8) -> Result<(), Error> {
        let before = self.read_slots()?;
        if !before.iter().any(|s| s.index == index && s.enabled) {
            return Err(Error::Invalid);
        }
        let orders: Vec<[u8; 6]> = before.iter().map(|s| s.order).collect();
        let wanted: Vec<[u8; 6]> = orders
            .iter()
            .map(|o| {
                let mut o = *o;
                o[3] = u8::from(o[0] == index);
                o
            })
            .collect();
        let write = |h: &mut Self, list: &[[u8; 6]]| {
            h.batch(|h| list.iter().try_for_each(|order| h.write(cmd::EQ_ORDER, order)))
        };
        let result = write(self, &wanted).and_then(|()| {
            self.state.slots = self.read_slots()?;
            let ok = self.state.active_slot().map(|s| s.index) == Some(index);
            if ok { Ok(()) } else { Err(Error::Mismatch(cmd::EQ_ORDER)) }
        });
        if result.is_err() {
            let _ = write(self, &orders);
            self.refresh_slots()?;
        }
        result
    }

    fn write_slot(&mut self, index: u8, bands: Bands) -> Result<(), Error> {
        let before = self.read_slots()?.into_iter().find(|s| s.index == index).ok_or(Error::Invalid)?;
        let write = |h: &mut Self, bands: &Bands| {
            let mut data = vec![index];
            data.extend(protocol::encode_bands(bands));
            h.batch(|h| {
                h.write(cmd::EQ_BANDS, &data)?;
                h.write(cmd::EQ_ORDER, &before.order)
            })
        };
        let result = write(self, &bands)
            .and_then(|()| if self.read_bands(index)? == bands { Ok(()) } else { Err(Error::Mismatch(cmd::EQ_BANDS)) });
        if result.is_err() {
            let _ = write(self, &before.bands);
        }
        self.refresh_slots()?;
        result
    }

    /// Ждёт событий с наушников не дольше `wait`.
    pub fn poll(&mut self, wait: Duration) -> Result<Vec<Event>, Error> {
        if self.frames.is_empty()
            && let Some(report) = self.link.recv(wait).map_err(Error::Link)?
            && let Some(frame) = protocol::parse(&report)
            && frame.kind == Kind::Event
        {
            self.frames.push(frame);
        }
        let mut events = Vec::new();
        for f in std::mem::take(&mut self.frames) {
            // После «не готов» прежнее значение вернёт следующий опрос.
            if f.data.first() == Some(&0xFF) {
                continue;
            }
            self.state.apply(f.command, &f.data);
            let s = &self.state;
            let event = match f.command {
                cmd::LINK => s.linked.map(Event::Link),
                cmd::BALANCE => s.balance.map(Event::Balance),
                cmd::MIC_MUTE => s.mic_muted.map(Event::MicMuted),
                cmd::ANC => Some(Event::Anc),
                cmd::BATTERY | cmd::CHARGING => Some(Event::Battery),
                cmd::EQ_SLOT | cmd::EQ_ORDER | cmd::EQ_BANDS => Some(Event::Equalizer),
                _ => Some(Event::Other),
            };
            events.extend(event);
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::FakeHeadset;

    fn ready() -> Headset<FakeHeadset> {
        let mut h = Headset::new(FakeHeadset::new(), true);
        h.reply_wait = Duration::from_millis(5);
        h.refresh().unwrap();
        h
    }

    #[test]
    fn reads_everything() {
        let h = ready();
        let s = &h.state;
        assert_eq!((s.linked, s.battery, s.charging), (Some(true), Some(76), Some(false)));
        assert_eq!(s.balance, Some(10));
        assert_eq!(s.firmware.as_deref(), Some("1.4.4.0"));
        assert_eq!(s.slots.len(), 6);
        assert_eq!(s.active_slot().unwrap().index, 1);
        assert!(s.wheel.is_some() && s.call_mix.is_some() && s.prompts.is_some() && s.mic_bands.is_some());
    }

    #[test]
    fn every_change_is_read_back() {
        let mut h = ready();
        let bands = [6, 5, 4, 0, -1, -2, -3, 0, 1, 2];
        for c in [
            Change::Balance(3),
            Change::Anc(Anc { mode: AncMode::Ambient, level: 2 }),
            Change::SelectSlot(3),
            Change::SlotBands(3, bands),
            Change::MicPreset(34),
            Change::MicBands(bands),
            Change::Sidetone(7),
            Change::AutoOff(30),
            Change::LowLatency(true),
            Change::Prompts(false),
            Change::DongleLed(2),
            Change::CallMix(1),
            Change::Wheel(2),
        ] {
            h.change(c.clone()).unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
        }
        let mut fresh = Headset::new(h.link, true);
        fresh.refresh().unwrap();
        let s = &fresh.state;
        assert_eq!((s.balance, s.sidetone, s.auto_off, s.wheel), (Some(3), Some(7), Some(30), Some(2)));
        assert_eq!(s.anc, Some(Anc { mode: AncMode::Ambient, level: 2 }));
        assert_eq!((s.low_latency, s.prompts), (Some(true), Some(false)));
        assert_eq!((s.dongle_led, s.call_mix), (Some(2), Some(1)));
        assert_eq!(s.mic_bands, Some(bands));
        let active = s.active_slot().unwrap();
        assert_eq!((active.index, active.bands), (3, bands));
        assert_eq!(s.slots.iter().filter(|s| s.active).count(), 1);
    }

    #[test]
    fn out_of_range_values_never_reach_the_headset() {
        let mut h = ready();
        let sent = h.link.sent;
        for c in [
            Change::Balance(21),
            Change::Sidetone(16),
            Change::AutoOff(255),
            Change::DongleLed(3),
            Change::CallMix(3),
            Change::Wheel(4),
            Change::MicPreset(0),
            Change::Anc(Anc { mode: AncMode::On, level: 5 }),
        ] {
            assert_eq!(h.change(c), Err(Error::Invalid));
        }
        assert_eq!(h.link.sent, sent);
        assert_eq!(h.change(Change::SelectSlot(8)), Err(Error::Invalid));
    }

    #[test]
    fn failed_equalizer_write_is_rolled_back() {
        let mut h = ready();
        let before = h.state.slots.clone();
        h.link.break_next_bands = true;
        assert_eq!(h.change(Change::SlotBands(1, [5; 10])), Err(Error::Mismatch(cmd::EQ_BANDS)));
        assert_eq!(h.state.slots, before);
        assert!(!h.link.batch_open);
    }

    #[test]
    fn wheel_and_buttons_arrive_as_events() {
        let mut h = ready();
        h.link.push(cmd::BALANCE, &[4]);
        h.link.push(cmd::MIC_MUTE, &[1]);
        // Событие посреди обмена не теряется и не путается с ответом.
        h.change(Change::Sidetone(2)).unwrap();
        let mut events = h.poll(Duration::ZERO).unwrap();
        events.extend(h.poll(Duration::ZERO).unwrap());
        assert_eq!(events, [Event::Balance(4), Event::MicMuted(true)]);
        assert_eq!(h.state.balance, Some(4));
    }

    #[test]
    fn not_ready_values_are_not_shown() {
        let mut h = ready();
        h.link.push(cmd::BALANCE, &[0xFF]);
        assert!(h.poll(Duration::ZERO).unwrap().is_empty());
        assert_eq!(h.state.balance, Some(10));
        h.link.off = true;
        h.refresh().unwrap();
        assert_eq!(h.state, State { linked: Some(false), ..State::default() });
    }

    #[test]
    fn unsupported_setting_is_just_missing() {
        let mut link = FakeHeadset::new();
        link.silent = vec![cmd::WHEEL];
        let mut h = Headset::new(link, true);
        h.reply_wait = Duration::from_millis(5);
        h.refresh().unwrap();
        assert_eq!(h.state.wheel, None);
        assert_eq!(h.state.balance, Some(10));
    }
}
