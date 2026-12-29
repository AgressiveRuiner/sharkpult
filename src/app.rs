//! Общее состояние и поток, который говорит с наушниками.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::headset::{Anc, AncMode, BALANCE_CENTER, BALANCE_MAX, Change, Error, Event, Headset, Link, State};
use crate::i18n::tr;
use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum Connection {
    #[default]
    None,
    /// Донгл на месте, наушники выключены.
    Off,
    Radio,
    Cable,
    Bluetooth,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Volume {
    /// Проценты, как в Windows.
    pub level: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Audio {
    pub game: Option<Volume>,
    pub chat: Option<Volume>,
    pub mic: Option<Volume>,
    /// Общий выход Bluetooth.
    pub bluetooth: Option<Volume>,
    /// Игра и чат уже разведены по своим выходам.
    pub defaults_set: bool,
    /// Звук Windows идёт не туда, где подключены наушники.
    pub elsewhere: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Game,
    Chat,
    Mic,
    Bluetooth,
}

/// Программа, которая играет в наушники. Пустой `exe` это системные звуки.
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolume {
    pub exe: String,
    pub name: String,
    pub volume: Volume,
}

/// Значок программы: ширина, высота, RGBA.
pub type Picture = Arc<(u32, u32, Vec<u8>)>;

#[derive(Debug, Clone)]
pub enum AudioCommand {
    AppLevel(String, u8),
    AppMute(String, bool),
    Level(Endpoint, u8),
    Mute(Endpoint, bool),
    /// Звук туда, где наушники: Game и Chat у донгла или Bluetooth.
    SetDefaults,
}

/// Что показать плашкой на экране.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Balance(u8),
    Anc(Anc),
    Mic { muted: bool },
    Slot(String),
    Battery(u8),
}

#[derive(Default)]
pub struct Shared {
    usb: Connection,
    pub headset: State,
    pub audio: Audio,
    pub apps: Vec<AppVolume>,
    pub icons: HashMap<String, Picture>,
    pub bluetooth_battery: Option<u8>,
    pub synapse: bool,
    pub settings: Settings,
    pub error: Option<(String, Instant)>,
    pub notices: Vec<Notice>,
    pub recent_apps: Vec<String>,
    /// Окно сейчас маленькое, у значка.
    pub panel: bool,
}

impl Shared {
    /// Донгл главнее: у него есть все настройки.
    pub fn connection(&self) -> Connection {
        match self.usb {
            Connection::Radio | Connection::Cable => self.usb,
            _ if self.audio.bluetooth.is_some() => Connection::Bluetooth,
            other => other,
        }
    }

    pub fn battery(&self) -> Option<u8> {
        match self.connection() {
            Connection::Bluetooth => self.bluetooth_battery,
            _ => self.headset.battery,
        }
    }

    pub fn balance(&self) -> Option<u8> {
        match self.connection() {
            Connection::Bluetooth => Some(self.settings.soft_balance),
            _ => self.headset.balance,
        }
    }
}

type Wake = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

/// Ручка для окна, трея и клавиш.
#[derive(Clone)]
pub struct App {
    shared: Arc<Mutex<Shared>>,
    device: Sender<Change>,
    audio: Sender<AudioCommand>,
    window: Wake,
    shell: Wake,
    watched: Arc<AtomicBool>,
}

impl App {
    pub fn new(settings: Settings) -> (Self, Receiver<Change>, Receiver<AudioCommand>) {
        let (device, device_rx) = std::sync::mpsc::channel();
        let (audio, audio_rx) = std::sync::mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared { settings, ..Shared::default() }));
        (
            Self { shared, device, audio, window: Wake::default(), shell: Wake::default(), watched: Arc::default() },
            device_rx,
            audio_rx,
        )
    }

    /// Окно на экране: только тогда громкость программ стоит опрашивать.
    pub fn watch(&self, on: bool) {
        self.watched.store(on, Ordering::Relaxed);
    }

    pub fn watched(&self) -> bool {
        self.watched.load(Ordering::Relaxed)
    }

    pub fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn on_change(&self, window: impl Fn() + Send + 'static) {
        *self.window.lock().unwrap() = Some(Box::new(window));
    }

    pub fn on_notice(&self, shell: impl Fn() + Send + 'static) {
        *self.shell.lock().unwrap() = Some(Box::new(shell));
    }

    pub fn changed(&self) {
        for wake in [&self.window, &self.shell] {
            if let Some(f) = wake.lock().unwrap().as_ref() {
                f();
            }
        }
    }

    pub fn notice(&self, notice: Notice) {
        {
            let mut s = self.lock();
            if !s.settings.osd {
                return;
            }
            // Важна только последняя: колесо присылает десяток событий подряд.
            s.notices.clear();
            s.notices.push(notice);
        }
        self.changed();
    }

    pub fn fail(&self, text: String) {
        self.lock().error = Some((text, Instant::now()));
        self.changed();
    }

    pub fn change(&self, change: Change) {
        let _ = self.device.send(change);
    }

    pub fn audio(&self, command: AudioCommand) {
        let _ = self.audio.send(command);
    }

    pub fn edit_settings(&self, edit: impl FnOnce(&mut Settings)) {
        let settings = {
            let mut s = self.lock();
            edit(&mut s.settings);
            s.settings.clone()
        };
        if let Err(e) = crate::settings::save(&settings) {
            self.fail(format!(
                "{}: {e}",
                tr("Настройки не сохранились", "Settings were not saved", "Setările nu s-au salvat")
            ));
        }
        self.changed();
    }

    pub fn set_balance(&self, value: u8) {
        let value = value.min(BALANCE_MAX);
        if self.lock().connection() == Connection::Bluetooth {
            self.lock().settings.soft_balance = value;
            self.changed();
        } else {
            self.change(Change::Balance(value));
        }
    }

    /// Для клавиш: сдвиг с плашкой.
    pub fn step_balance(&self, step: i8) {
        let Some(now) = self.lock().balance() else { return };
        let value = if step == 0 { BALANCE_CENTER } else { now.saturating_add_signed(step).min(BALANCE_MAX) };
        // Удержание клавиши обгоняет наушники, поэтому следующий шаг считаем от нового значения.
        if self.lock().connection() != Connection::Bluetooth {
            self.lock().headset.balance = Some(value);
        }
        self.set_balance(value);
        self.notice(Notice::Balance(value));
    }

    pub fn cycle_anc(&self) {
        let Some(anc) = self.lock().headset.anc else { return };
        let anc = Anc { mode: anc.mode.next(), ..anc };
        self.change(Change::Anc(anc));
        self.notice(Notice::Anc(anc));
    }

    pub fn toggle_mic(&self) {
        let Some(mic) = self.lock().audio.mic else { return };
        self.audio(AudioCommand::Mute(Endpoint::Mic, !mic.muted));
        self.notice(Notice::Mic { muted: !mic.muted });
    }
}

pub fn slot_name(index: u8) -> String {
    match index {
        0 => tr("Обычный", "Default", "Implicit").into(),
        1 => tr("Игра", "Game", "Joc").into(),
        2 => tr("Кино", "Movie", "Film").into(),
        3 => tr("Музыка", "Music", "Muzică").into(),
        4 => tr("Киберспорт", "Esports", "Esports").into(),
        n => format!("{} {}", tr("Свой", "Custom", "Propriu"), n - 4),
    }
}

pub fn describe(error: &Error) -> String {
    match error {
        Error::Link(_) => tr("Наушники отключились", "The headset disconnected", "Căștile s-au deconectat").into(),
        Error::NoReply(c) => {
            format!("{} (0x{c:02X})", tr("Наушники не ответили", "The headset did not reply", "Căștile nu au răspuns"))
        }
        Error::Rejected(c, s) => {
            let t = tr("Наушники отклонили настройку", "The headset refused the setting", "Căștile au refuzat setarea");
            format!("{t} (0x{c:02X}, {s})")
        }
        Error::Mismatch(c) => {
            let t = tr(
                "Настройка не сохранилась. Возможно, её перебил Synapse",
                "The setting did not stick. Synapse may have overwritten it",
                "Setarea nu s-a păstrat. Poate a fost suprascrisă de Synapse",
            );
            format!("{t} (0x{c:02X})")
        }
        Error::Invalid => tr(
            "Эта настройка сейчас недоступна",
            "This setting is not available now",
            "Setarea nu este disponibilă acum",
        )
        .into(),
    }
}

const POWER_PERIOD: Duration = Duration::from_secs(30);
const FULL_PERIOD: Duration = Duration::from_secs(300);

/// Держит связь с наушниками. `open` возвращает канал и признак «по радио».
pub fn device_loop<L: Link>(app: &App, rx: &Receiver<Change>, mut open: impl FnMut() -> Option<(L, bool)>) {
    loop {
        let Some((link, wireless)) = open() else {
            publish(app, Connection::None, &State::default());
            // Команды без наушников не копим.
            while rx.try_recv().is_ok() {}
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let mut headset = Headset::new(link, wireless);
        if let Err(e) = serve(app, rx, &mut headset, wireless) {
            publish(app, Connection::None, &State::default());
            if !matches!(e, Error::Link(_)) {
                app.fail(describe(&e));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn publish(app: &App, usb: Connection, state: &State) {
    {
        let mut s = app.lock();
        if s.usb == usb && s.headset == *state {
            return;
        }
        s.usb = usb;
        s.headset = state.clone();
    }
    app.changed();
}

fn serve<L: Link>(app: &App, rx: &Receiver<Change>, h: &mut Headset<L>, wireless: bool) -> Result<(), Error> {
    let on = if wireless { Connection::Radio } else { Connection::Cable };
    let show = |h: &Headset<L>| {
        publish(app, if h.state.linked == Some(true) { on } else { Connection::Off }, &h.state);
    };
    h.refresh()?;
    show(h);
    let (mut power, mut full) = (Instant::now(), Instant::now());
    let mut warned = false;
    loop {
        for change in coalesce(rx.try_iter()) {
            let latency = matches!(change, Change::LowLatency(_));
            match h.change(change) {
                Err(Error::Link(e)) => return Err(Error::Link(e)),
                Err(e) => app.fail(describe(&e)),
                Ok(()) => {}
            }
            show(h);
            if latency {
                // Донгл переподключает радиоканал, проверим режим после этого.
                full = Instant::now() - FULL_PERIOD + Duration::from_secs(3);
            }
        }
        let offline = h.state.linked != Some(true);
        if full.elapsed() >= FULL_PERIOD || (offline && power.elapsed() >= Duration::from_secs(5)) {
            h.refresh()?;
            (power, full) = (Instant::now(), Instant::now());
            show(h);
        } else if power.elapsed() >= POWER_PERIOD {
            if h.check_link()? {
                h.refresh_power()?;
            }
            power = Instant::now();
            show(h);
        }
        for event in h.poll(Duration::from_millis(40))? {
            match event {
                Event::Balance(v) => app.notice(Notice::Balance(v)),
                Event::MicMuted(muted) => app.notice(Notice::Mic { muted }),
                Event::Anc => {
                    if let Some(anc) = h.state.anc {
                        app.notice(Notice::Anc(anc));
                    }
                }
                Event::Equalizer => {
                    let before = h.state.active_slot().map(|s| s.index);
                    h.refresh_slots()?;
                    let now = h.state.active_slot().map(|s| s.index);
                    if let Some(i) = now
                        && now != before
                    {
                        app.notice(Notice::Slot(slot_name(i)));
                    }
                }
                // Сразу после включения наушники ещё не отвечают.
                Event::Link(true) => full = Instant::now() - FULL_PERIOD + Duration::from_millis(1500),
                Event::Link(false) => h.state = State { linked: Some(false), ..State::default() },
                Event::Battery | Event::Other => {}
            }
        }
        if let Some(b) = h.state.battery {
            let low = b <= 15 && h.state.charging != Some(true);
            if low && !warned {
                app.notice(Notice::Battery(b));
            }
            warned = low;
        }
        show(h);
    }
}

/// Ползунок шлёт десятки значений: до наушников доходит последнее каждого вида.
fn coalesce(commands: impl Iterator<Item = Change>) -> Vec<Change> {
    use std::mem::discriminant;
    let mut out: Vec<Change> = Vec::new();
    for c in commands {
        out.retain(|old| match (old, &c) {
            (Change::SlotBands(a, _), Change::SlotBands(b, _)) => a != b,
            (a, b) => discriminant(a) != discriminant(b),
        });
        out.push(c);
    }
    out
}

pub fn anc_name(mode: AncMode) -> &'static str {
    match mode {
        AncMode::Off => tr("Выключено", "Off", "Oprit"),
        AncMode::On => tr("Шумоподавление", "Noise cancelling", "Anulare zgomot"),
        AncMode::Ambient => tr("Прозрачность", "Ambient", "Ambiental"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::FakeHeadset;

    #[test]
    fn slider_flood_becomes_one_command() {
        let list = (0..20).map(Change::Balance);
        let list = list.chain([Change::Sidetone(3)]);
        let out = coalesce(list);
        assert_eq!(out.len(), 2);
        assert!(matches!(out[0], Change::Balance(19)));
    }

    #[test]
    fn worker_applies_changes_and_reports_state() {
        let (app, rx, _audio) = App::new(Settings::default());
        let worker = app.clone();
        std::thread::spawn(move || device_loop(&worker, &rx, || Some((FakeHeadset::new(), true))));
        let wait = |what: &str, ok: &dyn Fn(&Shared) -> bool| {
            let end = Instant::now() + Duration::from_secs(3);
            while !ok(&app.lock()) {
                assert!(Instant::now() < end, "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait("связь", &|s| s.connection() == Connection::Radio && s.balance() == Some(10));
        app.step_balance(-1);
        app.step_balance(-1);
        app.cycle_anc();
        wait("баланс", &|s| s.headset.balance == Some(8));
        wait("шум", &|s| s.headset.anc.is_some_and(|a| a.mode == AncMode::Ambient));
        app.step_balance(0);
        wait("центр", &|s| s.headset.balance == Some(10));
        assert!(app.lock().error.is_none());
    }

    #[test]
    fn bluetooth_balance_is_kept_by_the_program() {
        let (app, rx, _audio) = App::new(Settings::default());
        app.lock().audio.bluetooth = Some(Volume { level: 50, muted: false });
        assert_eq!(app.lock().connection(), Connection::Bluetooth);
        app.step_balance(3);
        assert_eq!(app.lock().balance(), Some(13));
        assert!(rx.try_recv().is_err());
    }
}
