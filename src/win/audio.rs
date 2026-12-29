//! Громкость Windows и баланс игры и чата по Bluetooth.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::{GUID, HRESULT, Interface, PCWSTR, Result, interface};

use super::icon;
use crate::app::{App, AppVolume, Audio, AudioCommand, Connection, Endpoint, Volume};
use crate::i18n::tr;
use crate::mix::{Mixer, follow, levels};
use crate::settings;

const MIX_FILE: &str = "mix.json";
const CONTEXT: GUID = GUID::from_u128(0x6f0a2c1e_55b0_4d39_9f0e_2a1c7b8d4e10);

/// Недокументированный, но неизменный с Windows 7 интерфейс выбора устройства по умолчанию.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    fn reserved1(&self) -> HRESULT;
    fn reserved2(&self) -> HRESULT;
    fn reserved3(&self) -> HRESULT;
    fn reserved4(&self) -> HRESULT;
    fn reserved5(&self) -> HRESULT;
    fn reserved6(&self) -> HRESULT;
    fn reserved7(&self) -> HRESULT;
    fn reserved8(&self) -> HRESULT;
    fn reserved9(&self) -> HRESULT;
    fn reserved10(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

struct Output {
    id: Vec<u16>,
    device: IMMDevice,
    volume: IAudioEndpointVolume,
}

impl Output {
    fn read(&self) -> Option<Volume> {
        unsafe {
            if self.device.GetState().ok()? != DEVICE_STATE_ACTIVE {
                return None;
            }
            let level = (self.volume.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u8;
            Some(Volume { level, muted: self.volume.GetMute().ok()?.as_bool() })
        }
    }
}

#[derive(Default)]
struct Outputs {
    game: Option<Output>,
    chat: Option<Output>,
    mic: Option<Output>,
    bluetooth: Option<Output>,
}

fn id_of(device: &IMMDevice) -> Result<Vec<u16>> {
    unsafe {
        let id = device.GetId()?;
        let mut wide = id.as_wide().to_vec();
        wide.push(0);
        CoTaskMemFree(Some(id.0.cast_const().cast()));
        Ok(wide)
    }
}

/// Куда отнести устройство. Имена задаёт прошивка, перевод Windows стоит перед скобкой.
pub fn classify(name: &str, capture: bool) -> Option<Endpoint> {
    let name = name.to_lowercase();
    if !name.contains("blackshark v3 pro") {
        return None;
    }
    let bluetooth = name.contains("v3 pro bt");
    match capture {
        true => Some(Endpoint::Mic),
        false if bluetooth => Some(Endpoint::Bluetooth),
        false if name.contains("- game") => Some(Endpoint::Game),
        false if name.contains("- chat") => Some(Endpoint::Chat),
        false => None,
    }
}

/// Какие устройства сейчас есть. Открывать их заново нужно, только если список изменился.
fn present(devices: &IMMDeviceEnumerator) -> Result<Vec<Id>> {
    let mut out = Vec::new();
    unsafe {
        let list = devices.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)?;
        for i in 0..list.GetCount()? {
            out.push(id_of(&list.Item(i)?)?);
        }
    }
    Ok(out)
}

fn scan(devices: &IMMDeviceEnumerator) -> Result<Outputs> {
    let mut out = Outputs::default();
    for capture in [false, true] {
        let flow = if capture { eCapture } else { eRender };
        unsafe {
            let list = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            for i in 0..list.GetCount()? {
                let device = list.Item(i)?;
                let Ok(name) = device.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&PKEY_Device_FriendlyName))
                else {
                    continue;
                };
                let name = name.to_string();
                let Some(kind) = classify(&name, capture) else { continue };
                let place = match kind {
                    Endpoint::Game => &mut out.game,
                    Endpoint::Chat => &mut out.chat,
                    Endpoint::Mic => &mut out.mic,
                    Endpoint::Bluetooth => &mut out.bluetooth,
                };
                // Микрофон донгла и стереовыход Bluetooth важнее гарнитурных.
                let better = !name.to_lowercase().contains("hands-free") && !name.contains("BT)");
                if place.is_some() && !better {
                    continue;
                }
                let Ok(volume) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else { continue };
                *place = Some(Output { id: id_of(&device)?, device, volume });
            }
        }
    }
    Ok(out)
}

type Id = Vec<u16>;
const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

fn defaults(devices: &IMMDeviceEnumerator) -> [Option<Id>; 3] {
    ROLES.map(|role| unsafe { devices.GetDefaultAudioEndpoint(eRender, role) }.and_then(|d| id_of(&d)).ok())
}

fn set_defaults(wanted: &[Option<Id>; 3]) -> Result<()> {
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        for (role, id) in ROLES.into_iter().zip(wanted) {
            if let Some(id) = id {
                policy.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok()?;
            }
        }
        Ok(())
    }
}

impl Outputs {
    fn ids(&self) -> Vec<Id> {
        [&self.game, &self.chat, &self.bluetooth].into_iter().flatten().map(|o| o.id.clone()).collect()
    }

    /// Выходы, которые слышно при этой связи.
    fn heard(&self, connection: Connection) -> Option<[Id; 3]> {
        match connection {
            Connection::Radio | Connection::Cable => {
                let game = self.game.as_ref()?.id.clone();
                let chat = self.chat.as_ref().map_or_else(|| game.clone(), |c| c.id.clone());
                Some([game.clone(), game, chat])
            }
            Connection::Bluetooth => {
                let id = self.bluetooth.as_ref()?.id.clone();
                Some([id.clone(), id.clone(), id])
            }
            _ => None,
        }
    }
}

/// Переводит звук Windows вслед за наушниками, один раз на каждую смену связи.
#[derive(Default)]
struct Follow {
    /// Bluetooth ли сейчас, и с какого времени.
    seen: Option<(bool, Instant)>,
    done: Option<bool>,
    before: Option<[Option<Id>; 3]>,
}

impl Follow {
    fn tick(&mut self, connection: Connection, heard: &[Id; 3], ours: &[Id], current: &[Option<Id>; 3]) -> Result<()> {
        let bluetooth = connection == Connection::Bluetooth;
        if self.seen.is_none_or(|s| s.0 != bluetooth) {
            self.seen = Some((bluetooth, Instant::now()));
        }
        // Связь может мигнуть, и донгл сразу после запуска ещё не опрошен.
        let steady = self.seen.is_some_and(|s| s.1.elapsed() > Duration::from_secs(3));
        if !steady || self.done == Some(bluetooth) {
            return Ok(());
        }
        self.done = Some(bluetooth);
        let wanted = follow(current, ours, heard, self.before.as_ref());
        if wanted.iter().any(Option::is_some) {
            self.before = Some(current.clone());
            set_defaults(&wanted)?;
        }
        Ok(())
    }
}

struct Session {
    /// Пусто у системных звуков.
    exe: String,
    pid: u32,
    volume: ISimpleAudioVolume,
}

/// Приложения, которые играют в это устройство.
fn sessions(device: &IMMDevice) -> Result<Vec<Session>> {
    let mut out = Vec::new();
    unsafe {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        for i in 0..list.GetCount()? {
            let control: IAudioSessionControl2 = list.GetSession(i)?.cast()?;
            if control.GetState()? == AudioSessionStateExpired {
                continue;
            }
            let pid = control.GetProcessId().unwrap_or(0);
            let exe = if control.IsSystemSoundsSession().0 == 0 {
                String::new()
            } else {
                let Some(exe) = super::exe_name(pid) else { continue };
                exe
            };
            out.push(Session { exe, pid, volume: control.cast()? });
        }
    }
    Ok(out)
}

/// Все программы с выходов наушников, одна строка на программу.
fn list_apps(devices: &[&IMMDevice], known: &mut HashMap<String, icon::Info>) -> Vec<AppVolume> {
    let mut out: Vec<AppVolume> = Vec::new();
    for s in devices.iter().flat_map(|d| sessions(d).unwrap_or_default()) {
        let (Ok(level), Ok(muted)) = (unsafe { (s.volume.GetMasterVolume(), s.volume.GetMute()) }) else { continue };
        let volume = Volume { level: (level * 100.0).round() as u8, muted: muted.as_bool() };
        if let Some(same) = out.iter_mut().find(|a| a.exe == s.exe) {
            same.volume.level = same.volume.level.max(volume.level);
            same.volume.muted &= volume.muted;
            continue;
        }
        let info = known.entry(s.exe.clone()).or_insert_with(|| icon::info(&s.exe, s.pid));
        out.push(AppVolume { exe: s.exe, name: info.name.clone(), volume });
    }
    // Системные звуки последними, остальные по имени: строки не прыгают под курсором.
    out.sort_by_key(|a| (a.exe.is_empty(), a.name.to_lowercase()));
    out
}

fn for_app(devices: &[&IMMDevice], exe: &str, set: impl Fn(&ISimpleAudioVolume) -> Result<()>) -> Result<()> {
    for s in devices.iter().flat_map(|d| sessions(d).unwrap_or_default()).filter(|s| s.exe == exe) {
        set(&s.volume)?;
    }
    Ok(())
}

struct SoftMix {
    mixer: Mixer,
    /// После падения первым делом возвращаем громкость.
    recover: bool,
    saved: HashMap<String, f32>,
}

impl SoftMix {
    fn load() -> Self {
        let saved: HashMap<String, f32> = std::fs::read(settings::dir().join(MIX_FILE))
            .ok()
            .and_then(|t| serde_json::from_slice(&t).ok())
            .unwrap_or_default();
        Self { recover: !saved.is_empty(), mixer: Mixer::restored(saved.clone()), saved }
    }

    fn save(&mut self) {
        let now = self.mixer.saved();
        if now != self.saved && settings::write(MIX_FILE, &serde_json::to_vec(&now).unwrap_or_default()).is_ok() {
            self.saved = now;
        }
    }

    fn apply(&mut self, device: &IMMDevice, balance: u8, chat_apps: &[String]) {
        let (game, chat) = levels(balance);
        if (balance == crate::headset::BALANCE_CENTER && self.mixer.is_empty()) || self.recover {
            if self.recover {
                self.restore(device);
                self.recover = false;
            }
            return;
        }
        let Ok(list) = sessions(device) else { return };
        // Системные звуки не трогаем.
        for Session { exe, volume, .. } in list.into_iter().filter(|s| !s.exe.is_empty()) {
            let is_chat = chat_apps.iter().any(|c| c.eq_ignore_ascii_case(&exe));
            let factor = if is_chat { chat } else { game };
            unsafe {
                let Ok(current) = volume.GetMasterVolume() else { continue };
                if let Some(v) = self.mixer.adjust(&exe, current, factor) {
                    let _ = volume.SetMasterVolume(v, &CONTEXT);
                }
            }
        }
        self.save();
    }

    fn restore(&mut self, device: &IMMDevice) {
        for Session { exe, volume, .. } in sessions(device).unwrap_or_default() {
            if let Some(base) = self.mixer.base(&exe) {
                let _ = unsafe { volume.SetMasterVolume(base, &CONTEXT) };
                self.mixer.forget(&exe);
            }
        }
        self.save();
    }
}

pub fn run(app: &App, commands: &Receiver<AudioCommand>, stop: &std::sync::atomic::AtomicBool) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(devices) = (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return;
    };
    let mut outputs = Outputs::default();
    let mut mix = SoftMix::load();
    let mut scanned: Option<Instant> = None;
    let mut slow: Option<Instant> = None;
    let mut known: HashMap<String, icon::Info> = HashMap::new();
    let mut listed: Option<Instant> = None;
    let mut following = Follow::default();
    let mut devices_seen: Vec<Id> = Vec::new();
    let mut first: Option<AudioCommand> = None;
    let mut mixed: Option<(Instant, u8)> = None;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        if scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            let now = present(&devices).unwrap_or_default();
            if now != devices_seen {
                match scan(&devices) {
                    Ok(o) => (outputs, devices_seen) = (o, now),
                    // Устройство пропало посреди опроса: повторим через две секунды.
                    Err(_) => (outputs, devices_seen) = (Outputs::default(), Vec::new()),
                }
            }
            scanned = Some(Instant::now());
        }
        for command in first.take().into_iter().chain(commands.try_iter()) {
            let place = |e| match e {
                Endpoint::Game => &outputs.game,
                Endpoint::Chat => &outputs.chat,
                Endpoint::Mic => &outputs.mic,
                Endpoint::Bluetooth => &outputs.bluetooth,
            };
            let missing = || windows::core::Error::from(windows::Win32::Foundation::ERROR_NOT_FOUND);
            let all: Vec<&IMMDevice> =
                [&outputs.game, &outputs.chat, &outputs.bluetooth].into_iter().flatten().map(|o| &o.device).collect();
            let result = unsafe {
                match command {
                    AudioCommand::Level(e, v) => place(e)
                        .as_ref()
                        .ok_or_else(missing)
                        .and_then(|o| o.volume.SetMasterVolumeLevelScalar(v.min(100) as f32 / 100.0, &CONTEXT)),
                    AudioCommand::Mute(e, on) => {
                        place(e).as_ref().ok_or_else(missing).and_then(|o| o.volume.SetMute(on, &CONTEXT))
                    }
                    AudioCommand::AppLevel(exe, v) => {
                        listed = None;
                        for_app(&all, &exe, |s| s.SetMasterVolume(v.min(100) as f32 / 100.0, &CONTEXT))
                    }
                    AudioCommand::AppMute(exe, on) => {
                        listed = None;
                        for_app(&all, &exe, |s| s.SetMute(on, &CONTEXT))
                    }
                    AudioCommand::SetDefaults => {
                        let heard = outputs.heard(app.lock().connection());
                        set_defaults(&heard.map_or([None, None, None], |h| h.map(Some)))
                    }
                }
            };
            if let Err(e) = result {
                let text = tr(
                    "Windows не приняла настройку звука",
                    "Windows refused the sound setting",
                    "Windows a refuzat setarea de sunet",
                );
                app.fail(format!("{text}: {}", e.message()));
            }
        }
        let (connection, follow_on) = {
            let s = app.lock();
            (s.connection(), s.settings.follow)
        };
        let current = defaults(&devices);
        let heard = outputs.heard(connection);
        if let Some(h) = heard.as_ref().filter(|_| follow_on)
            && let Err(e) = following.tick(connection, h, &outputs.ids(), &current)
        {
            let text = tr(
                "Не удалось перевести звук на наушники",
                "Could not switch the sound to the headset",
                "Sunetul nu a putut fi mutat pe căști",
            );
            app.fail(format!("{text}: {}", e.message()));
        }
        let read = |o: &Option<Output>| o.as_ref().and_then(Output::read);
        let audio = Audio {
            game: read(&outputs.game),
            chat: read(&outputs.chat),
            mic: read(&outputs.mic),
            bluetooth: read(&outputs.bluetooth),
            defaults_set: heard
                .as_ref()
                .is_some_and(|h| current[0].as_ref() == Some(&h[0]) && current[2].as_ref() == Some(&h[2])),
            elsewhere: heard.as_ref().is_some_and(|h| current[0].as_ref().is_none_or(|c| !h.contains(c))),
        };
        if app.watched() && listed.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            listed = Some(Instant::now());
            let all: Vec<&IMMDevice> =
                [&outputs.game, &outputs.chat, &outputs.bluetooth].into_iter().flatten().map(|o| &o.device).collect();
            let apps = list_apps(&all, &mut known);
            let mut s = app.lock();
            if s.apps != apps {
                for a in &apps {
                    if let Some(p) = known.get(&a.exe).and_then(|i| i.picture.clone()) {
                        s.icons.entry(a.exe.clone()).or_insert(p);
                    }
                }
                s.apps = apps;
                drop(s);
                app.changed();
            }
        }
        let (balance, chat, changed) = {
            let mut s = app.lock();
            let changed = s.audio != audio;
            s.audio = audio;
            let on = s.connection() == Connection::Bluetooth;
            (on.then_some(s.settings.soft_balance), s.settings.chat_apps.clone(), changed)
        };
        if changed {
            app.changed();
        }
        if let Some(bt) = &outputs.bluetooth {
            match balance {
                Some(b) if mixed.is_none_or(|(t, old)| old != b || t.elapsed() > Duration::from_secs(1)) => {
                    mixed = Some((Instant::now(), b));
                    mix.apply(&bt.device, b, &chat);
                }
                Some(_) => {}
                None if !mix.mixer.is_empty() => mix.restore(&bt.device),
                None => {}
            }
        }
        if slow.is_none_or(|t| t.elapsed() > Duration::from_secs(15)) {
            slow = Some(Instant::now());
            let battery = outputs.bluetooth.as_ref().and_then(|_| super::bluetooth_battery());
            let synapse = super::synapse_running();
            let mut s = app.lock();
            if (s.bluetooth_battery, s.synapse) != (battery, synapse) {
                (s.bluetooth_battery, s.synapse) = (battery, synapse);
                drop(s);
                app.changed();
            }
        }
        // Команда из окна будит сразу, иначе ползунок отставал бы от пальца.
        let pause = if app.watched() || balance.is_some() { 100 } else { 300 };
        match commands.recv_timeout(Duration::from_millis(pause)) {
            Ok(c) => first = Some(c),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if let Some(bt) = &outputs.bluetooth {
        mix.restore(&bt.device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_are_told_apart() {
        let c = |n| classify(n, false);
        assert_eq!(c("Динамики (BlackShark V3 Pro - Game)"), Some(Endpoint::Game));
        assert_eq!(c("Speakers (BlackShark V3 Pro - Chat)"), Some(Endpoint::Chat));
        assert_eq!(c("Наушники (BlackShark V3 Pro BT)"), Some(Endpoint::Bluetooth));
        assert_eq!(c("Динамики (Realtek(R) Audio)"), None);
        assert_eq!(classify("Микрофон (BlackShark V3 Pro - Chat)", true), Some(Endpoint::Mic));
    }
}
